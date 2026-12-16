//! Collapsible SQL console drawer.

use crate::gui::root::AceApp;
use crate::gui::state::WorkspaceSession;
use crate::gui::theme::Palette;
#[cfg(windows)]
use crate::gui::window_tab_drag::{hovered_placement, TabPlacement};
use crate::i18n::{t, tf, Msg};
use crate::views::MainViewTab;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::Input;
use gpui_kit::component::menu::{ContextMenuExt, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{
    h_flex, v_flex, Icon, Sizable as _,
};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;

impl AceApp {
    pub(super) fn render_console_drawer(
        &self,
        session: &WorkspaceSession,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let filter = session
            .console_filter
            .read(cx)
            .value()
            .to_string()
            .to_lowercase();
        let entries = session.console.snapshot();
        let filtered: Vec<_> = entries
            .into_iter()
            .rev()
            .filter(|e| {
                filter.is_empty()
                    || e.sql.to_lowercase().contains(&filter)
                    || e.database.to_lowercase().contains(&filter)
                    || e.error
                        .as_deref()
                        .map(|er| er.to_lowercase().contains(&filter))
                        .unwrap_or(false)
            })
            .collect();

        v_flex()
            .size_full()
            .bg(p.code_bg)
            .child(
                h_flex()
                    .h(px(30.))
                    .w_full()
                    .px(px(8.))
                    .gap(px(6.))
                    .items_center()
                    .bg(p.toolbar_bg)
                    .border_b_1()
                    .border_color(p.border)
                    .child(
                        Icon::new(Lucide::SquareTerminal)
                            .size(px(12.))
                            .text_color(p.text_muted),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(p.text_secondary)
                            .child(tf(
                                Msg::SqlConsoleCount,
                                &[("count", &filtered.len().to_string())],
                            )),
                    )
                    .child(
                        div()
                            .w(px(200.))
                            .child(Input::new(&session.console_filter).xsmall().cleanable(true)),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("con-copy")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Copy).size(px(12.)))
                            .label(t(Msg::Copy))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this.active_tab().session.as_ref() {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        s.console.as_text(),
                                    ));
                                }
                            })),
                    )
                    .child(
                        Button::new("con-clear")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::Trash).size(px(12.)))
                            .label(t(Msg::Clear))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this.active_tab().session.as_ref() {
                                    s.console.clear();
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("con-close")
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(Lucide::X).size(px(12.)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_console(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().p(px(8.)).gap(px(4.)).children(
                        filtered.into_iter().map(|entry| {
                            let entry = Rc::new(entry);
                            let ts = entry.timestamp.format("%H:%M:%S").to_string();
                            let has_err = entry.error.is_some();
                            let entry_to_open = entry.clone();
                            let entry_to_copy = entry.clone();
                            v_flex()
                                .id(SharedString::from(format!("con-row-{}", entry.id)))
                                .w_full()
                                .px(px(8.))
                                .py(px(5.))
                                .gap(px(2.))
                                .rounded(px(4.))
                                .when(has_err, |el| el.bg(p.danger_subtle))
                                .hover(|h| h.bg(p.hover_bg))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.load_sql_into_editor(
                                        entry_to_open.sql.clone(),
                                        window,
                                        cx,
                                    );
                                    this.set_main_tab(MainViewTab::CustomQuery, cx);
                                }))
                                .context_menu(move |menu, _, _| {
                                    let record = entry_to_copy.as_text();
                                    menu.item(PopupMenuItem::new(t(Msg::Copy)).on_click(
                                        move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                record.clone(),
                                            ));
                                        },
                                    ))
                                })
                                .child(
                                    h_flex()
                                        .gap(px(8.))
                                        .items_center()
                                        .child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(p.text_disabled)
                                                .child(ts),
                                        )
                                        .when(!entry.database.is_empty(), |el| {
                                            el.child(
                                                div()
                                                    .text_size(px(10.))
                                                    .text_color(p.accent)
                                                    .child(entry.database.clone()),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(p.text_muted)
                                                .child(format!("{} ms", entry.duration_ms)),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .font_family("Menlo")
                                        .text_color(p.text)
                                        .child(entry.sql.clone()),
                                )
                                .when_some(entry.error.clone(), |el, err| {
                                    el.child(
                                        div().text_size(px(11.)).text_color(p.danger).child(err),
                                    )
                                })
                        }),
                    )),
            )
            .into_any_element()
    }
}
