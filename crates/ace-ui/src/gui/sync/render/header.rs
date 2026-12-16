//! Sync workspace header (source/target selectors).

use crate::gui::design::CONTROL_SIZE;
use crate::gui::root::AceApp;
use crate::gui::sync::types::SyncState;
use crate::gui::theme::Palette;
use crate::i18n::{t, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button};
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _};
use gpui_kit::*;
use uuid::Uuid;

impl AceApp {
    pub(crate) fn render_sync_header(
        &self,
        tab_id: Uuid,
        s: &SyncState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let busy = s.running.is_some();
        let can_swap = !busy && s.target.is_some();
        let engine_badge = s.source.info.engine.display_name();

        h_flex()
            .w_full()
            .px(px(16.))
            .py(px(12.))
            .gap(px(12.))
            .items_center()
            .bg(p.toolbar_bg)
            .border_b_1()
            .border_color(p.border)
            // Source card
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                Icon::new(Lucide::Database)
                                    .size(px(12.))
                                    .text_color(p.accent),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(p.text_secondary)
                                    .child(t(Msg::SyncSourceReadOnly)),
                            )
                            .child(
                                div()
                                    .px(px(6.))
                                    .py(px(1.))
                                    .rounded(px(4.))
                                    .bg(p.surface_subtle)
                                    .text_size(px(10.))
                                    .text_color(p.text_muted)
                                    .child(engine_badge),
                            ),
                    )
                    .child(
                        Select::new(&s.source_select)
                            .with_size(CONTROL_SIZE)
                            .disabled(busy)
                            .placeholder(t(Msg::SyncChooseSource)),
                    ),
            )
            // Swap direction button
            .child(
                v_flex().pt(px(18.)).items_center().child(
                    Button::new("sync-swap")
                        .outline()
                        .small()
                        .disabled(!can_swap)
                        .icon(Icon::new(Lucide::ArrowLeftRight).size(px(13.)))
                        .tooltip(t(Msg::SyncSwapTooltip))
                        .on_click(cx.listener(move |app, _, window, cx| {
                            app.swap_sync_endpoints(tab_id, window, cx);
                        })),
                ),
            )
            // Target card
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(px(5.))
                    .child(
                        h_flex()
                            .gap(px(6.))
                            .items_center()
                            .child(
                                Icon::new(Lucide::ArrowRight)
                                    .size(px(12.))
                                    .text_color(p.danger),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if s.target.is_some() {
                                        p.danger
                                    } else {
                                        p.text_secondary
                                    })
                                    .child(t(Msg::SyncTargetWrite)),
                            ),
                    )
                    .child(
                        Select::new(&s.target_select)
                            .with_size(CONTROL_SIZE)
                            .disabled(busy || s.targets.is_empty())
                            .placeholder(t(Msg::SyncChooseTarget)),
                    ),
            )
            .into_any_element()
    }
}
