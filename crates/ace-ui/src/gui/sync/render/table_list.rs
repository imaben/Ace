//! Selectable table list for sync.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::root::AceApp;
use crate::gui::sync::messages::table_status_badge;
use crate::gui::sync::types::SyncState;
use crate::gui::theme::Palette;
use crate::i18n::{t, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn render_sync_table_list(
        &self,
        tab_id: Uuid,
        s: &SyncState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = s.running.is_some();
        let filter = s
            .table_filter
            .read(cx)
            .value()
            .to_string()
            .to_ascii_lowercase();
        let total = s.tables.len();
        let checked_count = s.tables.iter().filter(|(_, on)| *on).count();
        let all_checked = total > 0 && checked_count == total;
        let has_plan = s.plan.is_some();
        let mode = s.current_display_mode();

        let mut rows: Vec<AnyElement> = Vec::new();

        if has_plan {
            let overview_active = s.active_table.is_none();
            rows.push(
                h_flex()
                    .id("sync-overview-row")
                    .h(px(28.))
                    .w_full()
                    .px(px(10.))
                    .mb(px(4.))
                    .gap(px(7.))
                    .items_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(overview_active, |el| el.bg(p.selected_bg))
                    .when(!overview_active, |el| el.hover(|h| h.bg(p.hover_bg)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                            sync.active_table = None;
                            cx.notify();
                        }
                    }))
                    .child(Icon::new(Lucide::Columns3).size(px(12.)).text_color(
                        if overview_active {
                            p.accent
                        } else {
                            p.text_muted
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .when(overview_active, |el| {
                                el.font_weight(FontWeight::SEMIBOLD).text_color(p.text)
                            })
                            .when(!overview_active, |el| el.text_color(p.text_secondary))
                            .child(t(Msg::SyncOverview)),
                    )
                    .into_any_element(),
            );
            rows.push(
                div()
                    .w_full()
                    .h(px(1.))
                    .mb(px(4.))
                    .bg(p.hairline)
                    .into_any_element(),
            );
        }

        for (idx, (name, checked)) in s.tables.iter().enumerate() {
            if !filter.is_empty() && !name.to_ascii_lowercase().contains(&filter) {
                continue;
            }
            let table_plan = s
                .plan
                .as_ref()
                .and_then(|plan| plan.tables().iter().find(|tp| &tp.name == name));
            if s.only_diffs && has_plan {
                let keep = table_plan.is_some_and(|tp| {
                    tp.pending(mode) || tp.blocked.is_some() || !tp.notes.is_empty()
                });
                if !keep {
                    continue;
                }
            }

            let is_active = s.active_table.as_deref() == Some(name.as_str());
            let row_name = name.clone();
            let badge = table_plan.map(|tp| table_status_badge(tp, mode, p));

            rows.push(
                h_flex()
                    .id(SharedString::from(format!("sync-tbl-row-{idx}")))
                    .h(px(28.))
                    .w_full()
                    .px(px(8.))
                    .gap(px(6.))
                    .items_center()
                    .rounded(px(5.))
                    .when(is_active, |el| el.bg(p.selected_bg))
                    .when(!is_active, |el| el.hover(|h| h.bg(p.hover_bg)))
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                cx.stop_propagation();
                            })
                            .child(
                                Checkbox::new(SharedString::from(format!("sync-tbl-chk-{idx}")))
                                    .with_size(CONTROL_SIZE)
                                    .checked(*checked)
                                    .disabled(busy)
                                    .on_click(cx.listener(move |app, val: &bool, _, cx| {
                                        if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                            if let Some(entry) = sync.tables.get_mut(idx) {
                                                entry.1 = *val;
                                                sync.reset_plan();
                                                cx.notify();
                                            }
                                        }
                                    })),
                            ),
                    )
                    .child(
                        h_flex()
                            .id(SharedString::from(format!("sync-tbl-open-{idx}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .gap(px(6.))
                            .items_center()
                            .cursor_pointer()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                    if sync.plan.is_some() {
                                        sync.active_table = Some(row_name.clone());
                                    } else if !busy {
                                        if let Some(entry) = sync.tables.get_mut(idx) {
                                            entry.1 = !entry.1;
                                        }
                                    }
                                    cx.notify();
                                }
                            }))
                            .child(
                                Icon::new(Lucide::Table2)
                                    .size(px(12.))
                                    .text_color(if is_active { p.accent } else { p.text_muted }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .when(is_active, |el| {
                                        el.font_weight(FontWeight::MEDIUM).text_color(p.text)
                                    })
                                    .when(!is_active, |el| {
                                        el.text_color(if *checked {
                                            p.text
                                        } else {
                                            p.text_secondary
                                        })
                                    })
                                    .child(name.clone()),
                            )
                            .when_some(badge, |el, b| el.child(b)),
                    )
                    .into_any_element(),
            );
        }

        if rows.is_empty() {
            rows.push(
                div()
                    .px(px(12.))
                    .py(px(20.))
                    .text_xs()
                    .text_color(p.text_muted)
                    .child(if s.loading_tables {
                        t(Msg::SyncLoadingTables)
                    } else if s.tables.is_empty() {
                        t(Msg::NoTablesInDatabase)
                    } else {
                        t(Msg::SyncNoMatchingTables)
                    })
                    .into_any_element(),
            );
        }

        v_flex()
            .size_full()
            .bg(p.sidebar_bg)
            // Search box
            .child(
                div().px(px(10.)).pt(px(10.)).pb(px(6.)).child(
                    Input::new(&s.table_filter)
                        .with_size(CONTROL_SIZE)
                        .cleanable(true)
                        .prefix(
                            Icon::new(Lucide::Search)
                                .size(px(12.))
                                .text_color(p.text_muted),
                        ),
                ),
            )
            // Bulk selection & filter actions
            .child(
                h_flex()
                    .px(px(10.))
                    .pb(px(8.))
                    .gap(px(4.))
                    .items_center()
                    .border_b_1()
                    .border_color(p.hairline)
                    .child(
                        Button::new("sync-toggle-all")
                            .ghost()
                            .xsmall()
                            .disabled(busy || total == 0)
                            .label(if all_checked {
                                t(Msg::SyncClearAll)
                            } else {
                                t(Msg::SyncSelectAll)
                            })
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                    let target_val = !all_checked;
                                    for (_, v) in &mut sync.tables {
                                        *v = target_val;
                                    }
                                    sync.reset_plan();
                                    cx.notify();
                                }
                            })),
                    )
                    .when(has_plan, |el| {
                        el.child(
                            Button::new("sync-only-diffs")
                                .ghost()
                                .xsmall()
                                .toggled(s.only_diffs)
                                .label(t(Msg::SyncOnlyDiffs))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                        sync.only_diffs = !sync.only_diffs;
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(p.text_muted)
                            .child(format!("{checked_count}/{total}")),
                    ),
            )
            // Scrollable table list
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().p(px(6.)).gap(px(2.)).children(rows)),
            )
            .into_any_element()
    }
}
