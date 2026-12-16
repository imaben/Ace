//! Sync detail pane (overview, per-table, empty state).

use crate::gui::design::CONTROL_SIZE;
use crate::gui::root::AceApp;
use crate::gui::sync::messages::{stat_card, sync_note, table_status_badge};
use crate::gui::sync::types::SyncState;
use crate::gui::theme::Palette;
use crate::i18n::{t, t_str, tf, Msg};
use ace_sync::{Mode, Plan, TablePlan};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn render_sync_detail_pane(
        &self,
        tab_id: Uuid,
        s: &SyncState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(plan) = &s.plan else {
            return self.render_sync_empty_guide(tab_id, s, p, cx);
        };

        if let Some(active_name) = s.active_table.as_deref() {
            if let Some((table_idx, tp)) = plan
                .tables()
                .iter()
                .enumerate()
                .find(|(_, tp)| tp.name == active_name)
            {
                return self.render_sync_table_detail(tab_id, s, plan.mode(), table_idx, tp, p, cx);
            }
        }

        self.render_sync_overview(tab_id, plan, p, cx)
    }

    pub(crate) fn render_sync_empty_guide(
        &self,
        tab_id: Uuid,
        s: &SyncState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = s.running.is_some();
        let selected_count = s.tables.iter().filter(|(_, on)| *on).count();
        let no_targets = s.targets.is_empty();
        let ready = !busy && s.target.is_some() && selected_count > 0;

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(32.))
            .child(
                v_flex()
                    .w(px(480.))
                    .max_w_full()
                    .p(px(24.))
                    .gap(px(14.))
                    .rounded(px(10.))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .child(
                        h_flex()
                            .gap(px(10.))
                            .items_center()
                            .child(
                                div()
                                    .size(px(32.))
                                    .rounded(px(8.))
                                    .bg(p.accent_subtle)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(Lucide::ArrowLeftRight)
                                            .size(px(16.))
                                            .text_color(p.accent),
                                    ),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(t(Msg::SyncEmptyGuideTitle)),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(t(Msg::SyncEmptyGuideBody)),
                    )
                    .when(no_targets, |el| {
                        el.child(
                            v_flex()
                                .p(px(12.))
                                .gap(px(8.))
                                .rounded(px(8.))
                                .bg(p.surface_subtle)
                                .border_1()
                                .border_color(p.border)
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.warning)
                                        .child(t(Msg::SyncNoTargetsHint)),
                                )
                                .child(
                                    h_flex().child(
                                        Button::new("sync-open-new-tab")
                                            .outline()
                                            .small()
                                            .icon(Icon::new(Lucide::Plus).size(px(12.)))
                                            .label(t(Msg::NewConnectionTab))
                                            .on_click(cx.listener(|app, _, window, cx| {
                                                app.new_tab(window, cx);
                                            })),
                                    ),
                                ),
                        )
                    })
                    .when(ready, |el| {
                        el.child(
                            h_flex().pt(px(4.)).child(
                                Button::new("sync-empty-compare")
                                    .primary()
                                    .small()
                                    .icon(Icon::new(Lucide::Play).size(px(12.)))
                                    .label(t(Msg::SyncCompare))
                                    .on_click(cx.listener(move |app, _, window, cx| {
                                        app.start_sync(tab_id, false, window, cx);
                                    })),
                            ),
                        )
                    }),
            )
            .into_any_element()
    }

    pub(crate) fn render_sync_overview(
        &self,
        tab_id: Uuid,
        plan: &Plan,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mode = plan.mode();
        let mut pending_tables = 0usize;
        let mut skipped_tables = 0usize;
        let mut clean_tables = 0usize;
        let mut total_ddl = 0usize;
        let mut total_insert = 0u64;
        let mut total_update = 0u64;

        for tp in plan.tables() {
            if tp.blocked.is_some() {
                skipped_tables += 1;
            } else if tp.pending(mode) {
                pending_tables += 1;
                total_ddl += tp.selected_count();
                if let Some(c) = &tp.counts {
                    total_insert += c.insert;
                    if mode == Mode::Merge {
                        total_update += c.update;
                    }
                }
            } else {
                clean_tables += 1;
            }
        }

        let summary_line = tf(
            Msg::SyncTablesSummary,
            &[
                ("pending", &pending_tables.to_string()),
                ("skipped", &skipped_tables.to_string()),
                ("clean", &clean_tables.to_string()),
            ],
        );

        let mut cards = v_flex().w_full().p(px(20.)).gap(px(14.));

        // Top KPI cards
        cards = cards
            .child(
                v_flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(t(Msg::SyncOverview)),
                    )
                    .child(div().text_xs().text_color(p.text_muted).child(summary_line)),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap(px(10.))
                    .child(stat_card(
                        t(Msg::SyncConfirmTables),
                        pending_tables.to_string(),
                        if pending_tables > 0 {
                            p.accent
                        } else {
                            p.text_muted
                        },
                        p,
                    ))
                    .when(mode == Mode::Structure, |el| {
                        el.child(stat_card(
                            t(Msg::SyncConfirmDdlCount),
                            total_ddl.to_string(),
                            if total_ddl > 0 {
                                p.accent
                            } else {
                                p.text_muted
                            },
                            p,
                        ))
                    })
                    .when(mode != Mode::Structure, |el| {
                        el.child(stat_card(
                            t(Msg::SyncDataStatsInsert),
                            total_insert.to_string(),
                            if total_insert > 0 {
                                p.accent
                            } else {
                                p.text_muted
                            },
                            p,
                        ))
                        .child(stat_card(
                            if mode == Mode::Merge {
                                t(Msg::SyncDataStatsUpdate)
                            } else {
                                t(Msg::SyncDataStatsDiffKeep)
                            },
                            total_update.to_string(),
                            if total_update > 0 && mode == Mode::Merge {
                                p.warning
                            } else {
                                p.text_muted
                            },
                            p,
                        ))
                    })
                    .child(stat_card(
                        t(Msg::SyncConfirmSkipped),
                        skipped_tables.to_string(),
                        if skipped_tables > 0 {
                            p.danger
                        } else {
                            p.text_muted
                        },
                        p,
                    )),
            );

        // Per-table clickable rows
        let mut table_cards = v_flex().w_full().gap(px(8.));
        for (idx, tp) in plan.tables().iter().enumerate() {
            let name = tp.name.clone();
            let click_name = name.clone();
            let detail_text = if let Some(reason) = &tp.blocked {
                format!("{} · {}", t_str(Msg::SyncSkipped), sync_note(reason))
            } else if let Some(c) = &tp.counts {
                format!(
                    "{} {}  ·  {} {}  ·  {} {}  ·  {} {}",
                    t_str(Msg::SyncDataStatsInsert),
                    c.insert,
                    if mode == Mode::Merge {
                        t_str(Msg::SyncDataStatsUpdate)
                    } else {
                        t_str(Msg::SyncDataStatsDiffKeep)
                    },
                    c.update,
                    t_str(Msg::SyncDataStatsTargetOnly),
                    c.keep,
                    t_str(Msg::SyncDataStatsEqual),
                    c.equal
                )
            } else if !tp.ddl.is_empty() {
                let sel = tp.selected_count();
                format!(
                    "{} ({sel}/{})",
                    t_str(Msg::SyncDdlSectionTitle),
                    tp.ddl.len()
                )
            } else if !tp.notes.is_empty() {
                sync_note(&tp.notes[0])
            } else {
                t_str(Msg::SyncNoDifferences).to_string()
            };

            table_cards = table_cards.child(
                h_flex()
                    .id(SharedString::from(format!("sync-ov-card-{idx}")))
                    .w_full()
                    .px(px(14.))
                    .py(px(10.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(8.))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(if tp.blocked.is_some() {
                        p.danger
                    } else {
                        p.border
                    })
                    .cursor_pointer()
                    .hover(|h| h.bg(p.hover_bg))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                            sync.active_table = Some(click_name.clone());
                            cx.notify();
                        }
                    }))
                    .child(Icon::new(Lucide::Table2).size(px(14.)).text_color(
                        if tp.blocked.is_some() {
                            p.danger
                        } else if tp.pending(mode) {
                            p.accent
                        } else {
                            p.text_muted
                        },
                    ))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text)
                                    .child(name),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if tp.blocked.is_some() {
                                        p.danger
                                    } else {
                                        p.text_muted
                                    })
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(detail_text),
                            ),
                    )
                    .child(table_status_badge(tp, mode, p))
                    .child(
                        Icon::new(Lucide::ChevronRight)
                            .size(px(13.))
                            .text_color(p.text_disabled),
                    ),
            );
        }

        cards = cards.child(table_cards);

        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(cards)
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_sync_table_detail(
        &self,
        tab_id: Uuid,
        s: &SyncState,
        mode: Mode,
        table_idx: usize,
        tp: &TablePlan,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = s.running.is_some();
        let has_selected_ddl = tp.selected_count() > 0;
        let copy_table_name = tp.name.clone();

        let mut content = v_flex().w_full().p(px(20.)).gap(px(16.));

        // Detail Header
        content = content.child(
            h_flex()
                .w_full()
                .gap(px(10.))
                .items_center()
                .child(
                    Button::new("sync-back-overview")
                        .ghost()
                        .xsmall()
                        .icon(Icon::new(Lucide::ChevronLeft).size(px(13.)))
                        .label(t(Msg::SyncBackToOverview))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                sync.active_table = None;
                                cx.notify();
                            }
                        })),
                )
                .child(div().w(px(1.)).h(px(16.)).bg(p.hairline))
                .child(Icon::new(Lucide::Table2).size(px(15.)).text_color(p.accent))
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(tp.name.clone()),
                )
                .child(table_status_badge(tp, mode, p))
                .child(div().flex_1())
                .when(has_selected_ddl, |el| {
                    el.child(
                        Button::new("sync-copy-table-sql")
                            .outline()
                            .xsmall()
                            .icon(Icon::new(Lucide::Copy).size(px(12.)))
                            .label(t(Msg::SyncCopySql))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.copy_table_sync_sql(tab_id, &copy_table_name, cx);
                            })),
                    )
                }),
        );

        // Blocked banner
        if let Some(reason) = &tp.blocked {
            content = content.child(
                h_flex()
                    .w_full()
                    .p(px(12.))
                    .gap(px(10.))
                    .items_start()
                    .rounded(px(8.))
                    .bg(p.danger_subtle)
                    .border_1()
                    .border_color(p.danger)
                    .child(
                        Icon::new(Lucide::TriangleAlert)
                            .size(px(15.))
                            .text_color(p.danger),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.danger)
                                    .child(t(Msg::SyncSkipped)),
                            )
                            .child(div().text_xs().text_color(p.text).child(sync_note(reason))),
                    ),
            );
        }

        // Data comparison counts & samples
        if let Some(c) = &tp.counts {
            content = content.child(
                h_flex()
                    .w_full()
                    .gap(px(10.))
                    .child(stat_card(
                        t(Msg::SyncDataStatsInsert),
                        c.insert.to_string(),
                        if c.insert > 0 { p.accent } else { p.text_muted },
                        p,
                    ))
                    .child(stat_card(
                        if mode == Mode::Merge {
                            t(Msg::SyncDataStatsUpdate)
                        } else {
                            t(Msg::SyncDataStatsDiffKeep)
                        },
                        c.update.to_string(),
                        if c.update > 0 && mode == Mode::Merge {
                            p.warning
                        } else {
                            p.text_muted
                        },
                        p,
                    ))
                    .child(stat_card(
                        t(Msg::SyncDataStatsTargetOnly),
                        c.keep.to_string(),
                        p.text_secondary,
                        p,
                    ))
                    .child(stat_card(
                        t(Msg::SyncDataStatsEqual),
                        c.equal.to_string(),
                        p.success,
                        p,
                    )),
            );

            if !c.examples.is_empty() {
                content = content.child(
                    v_flex()
                        .w_full()
                        .p(px(12.))
                        .gap(px(8.))
                        .rounded(px(8.))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.text_secondary)
                                .child(t(Msg::SyncDataSamplesTitle)),
                        )
                        .child(v_flex().gap(px(4.)).children(c.examples.iter().map(|ex| {
                            div()
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .bg(p.surface_subtle)
                                .font_family("Menlo")
                                .text_xs()
                                .text_color(p.text)
                                .child(ex.clone())
                        }))),
                );
            }

            let sql_templates: Vec<&String> = c
                .insert_sql
                .iter()
                .chain(c.update_sql.iter().filter(|_| mode == Mode::Merge))
                .collect();
            if !sql_templates.is_empty() {
                content = content.child(
                    v_flex()
                        .w_full()
                        .p(px(12.))
                        .gap(px(8.))
                        .rounded(px(8.))
                        .bg(p.card_bg)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            h_flex()
                                .gap(px(6.))
                                .items_center()
                                .child(
                                    Icon::new(Lucide::FileCode)
                                        .size(px(13.))
                                        .text_color(p.accent),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.text_secondary)
                                        .child(t(Msg::SyncSqlTemplatesTitle)),
                                ),
                        )
                        .children(sql_templates.into_iter().map(|sql| {
                            div()
                                .w_full()
                                .p(px(10.))
                                .rounded(px(6.))
                                .bg(p.code_bg)
                                .border_1()
                                .border_color(p.hairline)
                                .font_family("Menlo")
                                .text_xs()
                                .text_color(p.text)
                                .child(sql.clone())
                        })),
                );
            }
        }

        // DDL statements section
        if !tp.ddl.is_empty() {
            let mut ddl_box = v_flex().w_full().gap(px(8.)).child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        Icon::new(Lucide::FileCode)
                            .size(px(13.))
                            .text_color(p.accent),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(p.text_secondary)
                            .child(t(Msg::SyncDdlSectionTitle)),
                    ),
            );

            for (stmt_idx, line) in tp.ddl.iter().enumerate() {
                let selected = tp.selected(stmt_idx);
                ddl_box =
                    ddl_box.child(
                        h_flex()
                            .id(SharedString::from(format!(
                                "sync-ddl-card-{table_idx}-{stmt_idx}"
                            )))
                            .w_full()
                            .p(px(10.))
                            .gap(px(10.))
                            .items_start()
                            .rounded(px(7.))
                            .bg(if selected {
                                p.code_bg
                            } else {
                                p.surface_subtle
                            })
                            .border_1()
                            .border_color(if selected { p.border } else { p.hairline })
                            .child(
                                div().pt(px(1.)).child(
                                    Checkbox::new(SharedString::from(format!(
                                        "sync-ddl-chk-{table_idx}-{stmt_idx}"
                                    )))
                                    .with_size(CONTROL_SIZE)
                                    .checked(selected)
                                    .disabled(busy)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                            if let Some(plan) = &mut sync.plan {
                                                plan.toggle(table_idx, stmt_idx);
                                                cx.notify();
                                            }
                                        }
                                    })),
                                ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family("Menlo")
                                    .text_xs()
                                    .text_color(if selected { p.text } else { p.text_muted })
                                    .child(format!("{line};")),
                            ),
                    );
            }
            content = content.child(ddl_box);
        }

        // Notes / warnings
        if !tp.notes.is_empty() {
            content = content.child(
                v_flex()
                    .w_full()
                    .p(px(12.))
                    .gap(px(6.))
                    .rounded(px(8.))
                    .bg(p.surface_subtle)
                    .border_1()
                    .border_color(p.border)
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .child(Icon::new(Lucide::Info).size(px(13.)).text_color(p.warning))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.warning)
                                    .child(t(Msg::SyncNotesTitle)),
                            ),
                    )
                    .children(tp.notes.iter().map(|note| {
                        div()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(format!("• {}", sync_note(note)))
                    })),
            );
        }

        // Clean state when no differences
        if tp.blocked.is_none() && tp.counts.is_none() && tp.ddl.is_empty() && tp.notes.is_empty() {
            content = content.child(
                h_flex()
                    .w_full()
                    .p(px(16.))
                    .gap(px(10.))
                    .items_center()
                    .rounded(px(8.))
                    .bg(p.card_bg)
                    .border_1()
                    .border_color(p.border)
                    .child(
                        Icon::new(Lucide::CircleCheck)
                            .size(px(16.))
                            .text_color(p.success),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(t(Msg::SyncNoDifferences)),
                    ),
            );
        }

        div()
            .size_full()
            .overflow_y_scrollbar()
            .child(content)
            .into_any_element()
    }
}
