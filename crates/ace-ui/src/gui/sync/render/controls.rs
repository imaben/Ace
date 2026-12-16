//! Sync scope, policy, and action controls.

use crate::gui::root::AceApp;
use crate::gui::sync::types::{DataPolicy, SyncScope, SyncState};
use crate::gui::theme::Palette;
use crate::i18n::{t, Msg};
use ace_sync::Mode;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::{h_flex, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn render_sync_controls(
        &self,
        tab_id: Uuid,
        s: &SyncState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = s.running.is_some();
        let selected_count = s.tables.iter().filter(|(_, v)| *v).count();
        let show_policy = s.scope != SyncScope::Structure;
        let in_data_phase = s.scope == SyncScope::StructureAndData
            && s.plan
                .as_ref()
                .is_some_and(|plan| plan.mode() != Mode::Structure);

        let scope_buttons = [
            (SyncScope::Structure, t(Msg::SyncScopeStructure)),
            (
                SyncScope::StructureAndData,
                t(Msg::SyncScopeStructureAndData),
            ),
            (SyncScope::Data, t(Msg::SyncScopeData)),
        ];
        let policy_buttons = [
            (DataPolicy::InsertOnly, t(Msg::SyncPolicyInsertOnly)),
            (
                DataPolicy::InsertAndUpdate,
                t(Msg::SyncPolicyInsertAndUpdate),
            ),
        ];

        h_flex()
            .w_full()
            .px(px(16.))
            .py(px(8.))
            .gap(px(16.))
            .items_center()
            .bg(p.window_bg)
            .border_b_1()
            .border_color(p.border)
            // Scope segmented group
            .child(
                h_flex()
                    .gap(px(6.))
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_muted)
                            .child(t(Msg::SyncScopeLabel)),
                    )
                    .child(
                        h_flex()
                            .gap(px(2.))
                            .p(px(2.))
                            .rounded(px(6.))
                            .bg(p.surface_subtle)
                            .children(scope_buttons.into_iter().enumerate().map(
                                |(idx, (scope, label))| {
                                    let active = s.scope == scope;
                                    let btn = Button::new(("sync-scope", idx))
                                        .xsmall()
                                        .disabled(busy)
                                        .selected(active)
                                        .label(label)
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                                if sync.scope != scope {
                                                    sync.scope = scope;
                                                    sync.reset_plan();
                                                    cx.notify();
                                                }
                                            }
                                        }));
                                    if active {
                                        btn.primary()
                                    } else {
                                        btn.ghost()
                                    }
                                },
                            )),
                    ),
            )
            // Data write policy (when data sync is involved)
            .when(show_policy, |el| {
                el.child(div().w(px(1.)).h(px(18.)).bg(p.hairline)).child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(t(Msg::SyncPolicyLabel)),
                        )
                        .child(
                            h_flex()
                                .gap(px(2.))
                                .p(px(2.))
                                .rounded(px(6.))
                                .bg(p.surface_subtle)
                                .children(policy_buttons.into_iter().enumerate().map(
                                    |(idx, (policy, label))| {
                                        let active = s.data_policy == policy;
                                        let btn = Button::new(("sync-policy", idx))
                                            .xsmall()
                                            .disabled(busy)
                                            .selected(active)
                                            .label(label)
                                            .on_click(cx.listener(move |app, _, _, cx| {
                                                if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                                    if sync.data_policy != policy {
                                                        sync.data_policy = policy;
                                                        sync.reset_plan();
                                                        cx.notify();
                                                    }
                                                }
                                            }));
                                        if active {
                                            btn.primary()
                                        } else {
                                            btn.ghost()
                                        }
                                    },
                                )),
                        )
                        .child(
                            Checkbox::new("sync-use-transaction")
                                .xsmall()
                                .label(t(Msg::SyncUseTransaction))
                                .checked(s.use_transaction)
                                .disabled(busy)
                                .on_click(cx.listener(move |app, checked: &bool, _, cx| {
                                    if let Some(sync) = app.sync_by_tab_mut(tab_id) {
                                        sync.use_transaction = *checked;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
            })
            // Combined-mode 2-step indicator
            .when(s.scope == SyncScope::StructureAndData, |el| {
                el.child(div().w(px(1.)).h(px(18.)).bg(p.hairline)).child(
                    h_flex()
                        .gap(px(6.))
                        .items_center()
                        .child(
                            div()
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .text_size(px(11.))
                                .when(!in_data_phase, |d| {
                                    d.bg(p.accent_subtle)
                                        .text_color(p.accent)
                                        .font_weight(FontWeight::MEDIUM)
                                })
                                .when(in_data_phase, |d| d.text_color(p.success))
                                .child(t(Msg::SyncStepStructure)),
                        )
                        .child(
                            Icon::new(Lucide::ChevronRight)
                                .size(px(11.))
                                .text_color(p.text_disabled),
                        )
                        .child(
                            div()
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .text_size(px(11.))
                                .when(in_data_phase, |d| {
                                    d.bg(p.accent_subtle)
                                        .text_color(p.accent)
                                        .font_weight(FontWeight::MEDIUM)
                                })
                                .when(!in_data_phase, |d| d.text_color(p.text_muted))
                                .child(t(Msg::SyncStepData)),
                        ),
                )
            })
            .child(div().flex_1())
            // Quick Compare trigger
            .child(
                Button::new("sync-top-compare")
                    .outline()
                    .small()
                    .loading(busy && !s.running_apply)
                    .disabled(busy || s.target.is_none() || selected_count == 0)
                    .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                    .label(if s.plan.is_some() {
                        t(Msg::SyncRecompare)
                    } else {
                        t(Msg::SyncCompare)
                    })
                    .on_click(cx.listener(move |app, _, window, cx| {
                        app.start_sync(tab_id, false, window, cx);
                    })),
            )
            .into_any_element()
    }

}
