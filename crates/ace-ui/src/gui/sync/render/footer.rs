//! Sync workspace status footer.

use crate::gui::root::AceApp;
use crate::gui::sync::types::SyncState;
use crate::gui::theme::Palette;
use crate::i18n::{t, tf, Msg};
use ace_driver::CancelToken;
use ace_sync::{Mode, Plan};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn render_sync_footer(
        &self,
        tab_id: Uuid,
        s: &SyncState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = s.running.is_some();
        let selected_count = s.tables.iter().filter(|(_, v)| *v).count();
        let mode = s.current_display_mode();
        let pending_tables = s
            .plan
            .as_ref()
            .map(|plan| plan.tables().iter().filter(|t| t.pending(mode)).count())
            .unwrap_or(0);
        let can_export = s.plan.as_ref().is_some_and(Plan::has_sql);
        let can_apply = s.plan.as_ref().is_some_and(Plan::pending);

        let safety_hint = if mode == Mode::Structure {
            t(Msg::SyncSafetyHintDdl)
        } else {
            t(Msg::SyncSafetyHintData)
        };

        let status_text = if !s.status.is_empty() {
            s.status.clone()
        } else {
            safety_hint.to_string()
        };

        h_flex()
            .h(px(46.))
            .w_full()
            .px(px(16.))
            .gap(px(12.))
            .items_center()
            .bg(p.toolbar_bg)
            .border_t_1()
            .border_color(p.border)
            .child(
                h_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .items_center()
                    .when(busy, |el| {
                        el.child(
                            Icon::new(Lucide::LoaderCircle)
                                .size(px(13.))
                                .text_color(p.accent),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_xs()
                            .text_color(if s.status_is_error {
                                p.danger
                            } else if !s.status.is_empty() {
                                p.accent
                            } else {
                                p.text_muted
                            })
                            .child(status_text),
                    ),
            )
            .when(busy, |el| {
                let stopping = s.running.as_ref().is_some_and(CancelToken::is_cancelled);
                el.child(
                    Button::new("sync-stop")
                        .danger()
                        .small()
                        .disabled(stopping)
                        .icon(Icon::new(Lucide::CircleStop).size(px(13.)))
                        .label(if stopping {
                            t(Msg::SyncStopping)
                        } else {
                            t(Msg::StopQuery)
                        })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.stop_sync(tab_id, cx);
                        })),
                )
            })
            .when(!busy, |el| {
                el.when(can_export, |el| {
                    el.child(
                        Button::new("sync-export-sql")
                            .outline()
                            .small()
                            .icon(Icon::new(Lucide::Download).size(px(13.)))
                            .label(t(Msg::SyncExportSql))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.save_sync_ddl(tab_id, window, cx);
                            })),
                    )
                })
                .child(
                    Button::new("sync-compare-btn")
                        .outline()
                        .small()
                        .disabled(s.target.is_none() || selected_count == 0)
                        .label(if s.plan.is_some() {
                            t(Msg::SyncRecompare)
                        } else {
                            t(Msg::SyncCompare)
                        })
                        .on_click(cx.listener(move |app, _, window, cx| {
                            app.start_sync(tab_id, false, window, cx);
                        })),
                )
                .child(
                    Button::new("sync-apply-btn")
                        .primary()
                        .small()
                        .disabled(!can_apply)
                        .label(if pending_tables > 0 {
                            SharedString::from(tf(
                                Msg::SyncApplyCount,
                                &[("count", &pending_tables.to_string())],
                            ))
                        } else {
                            t(Msg::SyncApply)
                        })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.request_sync_apply_confirm(tab_id, cx);
                        })),
                )
            })
            .into_any_element()
    }
}
