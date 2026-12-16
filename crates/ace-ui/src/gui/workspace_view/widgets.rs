//! Shared workspace chrome helpers.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::root::AceApp;
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::views::MainViewTab;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::{
    h_flex, v_flex, Icon, StyleSized as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

pub(super) fn tab_icon(tab: MainViewTab) -> Lucide {
    match tab {
        MainViewTab::Structure => Lucide::Columns3,
        MainViewTab::Content => Lucide::Table,
        MainViewTab::Relations => Lucide::Link2,
        MainViewTab::Triggers => Lucide::Zap,
        MainViewTab::TableInfo => Lucide::Info,
        MainViewTab::CustomQuery => Lucide::Terminal,
    }
}

pub(super) fn section_header(title: impl Into<SharedString>, count: Option<String>, p: Palette) -> AnyElement {
    let title: SharedString = title.into();
    h_flex()
        .h(px(28.))
        .w_full()
        .px(px(10.))
        .gap(px(6.))
        .items_center()
        .bg(p.header_bg)
        .border_b_1()
        .border_color(p.border)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.text_secondary)
                .child(title),
        )
        .when_some(count, |el, c| {
            el.child(
                div()
                    .px(px(5.))
                    .py(px(1.))
                    .rounded(px(4.))
                    .bg(p.surface_subtle)
                    .text_size(px(10.))
                    .text_color(p.text_muted)
                    .child(c),
            )
        })
        .into_any_element()
}

pub(super) fn empty_view(msg: impl Into<SharedString>, p: Palette) -> AnyElement {
    let msg: SharedString = msg.into();
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .bg(p.window_bg)
        .child(
            Icon::new(Lucide::Table2)
                .size(px(24.))
                .text_color(p.text_disabled),
        )
        .child(div().text_xs().text_color(p.text_muted).child(msg))
        .into_any_element()
}

pub(super) fn info_kv(k: impl Into<SharedString>, v: &str, p: Palette) -> AnyElement {
    let k: SharedString = k.into();
    h_flex()
        .w_full()
        .gap(px(8.))
        .items_center()
        .child(
            div()
                .w(px(120.))
                .text_xs()
                .text_color(p.text_muted)
                .child(k),
        )
        .child(
            div()
                .flex_1()
                .text_xs()
                .text_color(p.text)
                .child(v.to_string()),
        )
        .into_any_element()
}

pub(super) fn format_compact_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

pub(super) fn one_line_trim(s: &str, max: usize) -> String {
    let flat: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > max {
        format!("{}…", flat.chars().take(max).collect::<String>())
    } else {
        flat
    }
}

/// PopupMenu hardcodes .text_sm() and has no Sizable impl in gpui-component
/// 0.10, so the default menu is one step larger than Ace chrome (CONTROL_SIZE
/// is Size::XSmall, mapped to text_xs). Render item labels with that control size.
pub(super) fn xsmall_popup_item(label: impl Into<SharedString>) -> PopupMenuItem {
    let label = label.into();
    let shown = label.clone();
    PopupMenuItem::element(move |_, _| div().button_text_size(CONTROL_SIZE).child(shown.clone()))
}

pub(super) fn toolbar_menu_item(
    label: impl Into<SharedString>,
    icon: Lucide,
    app: Entity<AceApp>,
    f: impl Fn(&mut AceApp, &mut Window, &mut Context<AceApp>) + 'static,
) -> PopupMenuItem {
    xsmall_popup_item(label)
        .icon(Icon::new(icon).size(px(13.)))
        .on_click(move |_, window, cx| {
            app.update(cx, |this, cx| f(this, window, cx));
        })
}

