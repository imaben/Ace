//! Confirm dialog before applying sync changes.

use crate::gui::modals::{kv_line, modal_shell};
use crate::gui::root::AceApp;
use crate::gui::state::ModalState;
use crate::gui::theme::Palette;
use crate::i18n::{t, t_str, tf, Msg};
use ace_sync::Mode;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_sync_confirm_modal(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let ModalState::ConfirmSyncApply(cfg) = modal else {
            return None;
        };
        let tab_id = cfg.tab_id;
        let mode_label = match cfg.mode {
            Mode::Structure => t_str(Msg::SyncScopeStructure),
            Mode::Insert => t_str(Msg::SyncPolicyInsertOnly),
            Mode::Merge => t_str(Msg::SyncPolicyInsertAndUpdate),
        };
        let safety_hint = if cfg.mode == Mode::Structure {
            t(Msg::SyncSafetyHintDdl)
        } else {
            t(Msg::SyncSafetyHintData)
        };

        let mut summary =
            v_flex()
                .w_full()
                .gap(px(12.))
                // Source → Target card
                .child(
                    v_flex()
                        .w_full()
                        .p(px(12.))
                        .gap(px(8.))
                        .rounded(px(8.))
                        .bg(p.surface_subtle)
                        .border_1()
                        .border_color(p.border)
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .items_center()
                                .child(
                                    div()
                                        .w(px(82.))
                                        .flex_shrink_0()
                                        .text_xs()
                                        .text_color(p.text_muted)
                                        .child(t(Msg::SyncConfirmSource)),
                                )
                                .child(
                                    div().flex_1().min_w_0().text_xs().text_color(p.text).child(
                                        format!("{} · {}", cfg.engine_name, cfg.source_label),
                                    ),
                                ),
                        )
                        .child(div().w_full().h(px(1.)).bg(p.hairline))
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .items_center()
                                .child(
                                    div()
                                        .w(px(82.))
                                        .flex_shrink_0()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(p.danger)
                                        .child(t(Msg::SyncConfirmTarget)),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .px(px(8.))
                                        .py(px(4.))
                                        .rounded(px(5.))
                                        .bg(p.danger_subtle)
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(p.danger)
                                        .child(cfg.target_label.clone()),
                                ),
                        ),
                )
                // Operation counts
                .child(
                    v_flex()
                        .w_full()
                        .gap(px(6.))
                        .px(px(4.))
                        .child(kv_line(t(Msg::SyncConfirmMode), mode_label, p))
                        .child(kv_line(
                            t(Msg::SyncConfirmTables),
                            &cfg.table_count.to_string(),
                            p,
                        ))
                        .when(cfg.mode == Mode::Structure, |el| {
                            el.child(kv_line(
                                t(Msg::SyncConfirmDdlCount),
                                &cfg.ddl_count.to_string(),
                                p,
                            ))
                        })
                        .when(cfg.mode != Mode::Structure, |el| {
                            let rows_text = tf(
                                Msg::SyncConfirmRowsDetail,
                                &[
                                    ("insert", &cfg.insert_rows.to_string()),
                                    ("update", &cfg.update_rows.to_string()),
                                ],
                            );
                            el.child(kv_line(t(Msg::SyncConfirmRowChanges), &rows_text, p))
                        })
                        .when(cfg.skipped_count > 0, |el| {
                            el.child(kv_line(
                                t(Msg::SyncConfirmSkipped),
                                &cfg.skipped_count.to_string(),
                                p,
                            ))
                        }),
                );

        summary = summary.child(
            h_flex()
                .w_full()
                .p(px(10.))
                .gap(px(8.))
                .items_start()
                .rounded(px(6.))
                .bg(p.danger_subtle)
                .border_1()
                .border_color(p.danger)
                .child(
                    Icon::new(Lucide::TriangleAlert)
                        .size(px(14.))
                        .text_color(p.danger),
                )
                .child(
                    div()
                        .flex_1()
                        .text_xs()
                        .text_color(p.text)
                        .child(safety_hint),
                ),
        );

        let footer = h_flex()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                Button::new("sync-cfm-cancel")
                    .outline()
                    .small()
                    .label(t(Msg::Cancel))
                    .on_click(cx.listener(|app, _, _, cx| app.close_modal(cx))),
            )
            .child(
                Button::new("sync-cfm-go")
                    .danger()
                    .small()
                    .label(t(Msg::SyncConfirmAction))
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.close_modal(cx);
                        app.start_sync(tab_id, true, window, cx);
                    })),
            );

        Some(modal_shell(
            t(Msg::SyncConfirmTitle),
            px(520.),
            p,
            cx,
            summary.into_any_element(),
            footer.into_any_element(),
        ))
    }
}
