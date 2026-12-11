//! Confirm / notice dialogs.

use crate::gui::modals::modal_shell;
use crate::gui::root::AceApp;
use crate::gui::state::{ModalState, NoticeTone};
use crate::gui::theme::Palette;
use crate::i18n::{t, t_str, tf, Msg};
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{h_flex, v_flex, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_confirm_modals(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        Some(match modal {
            ModalState::Confirm {
                title,
                message,
                confirm_label,
                sql,
                ..
            } => {
                let width = if sql.is_some() { px(560.) } else { px(400.) };
                modal_shell(
                    title.clone(),
                    width,
                    p,
                    cx,
                    v_flex()
                        .gap(px(10.))
                        .child(
                            div()
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(message.clone()),
                        )
                        .when_some(sql.clone(), |el, sql| {
                            el.child(
                                div()
                                    .w_full()
                                    .p(px(10.))
                                    .rounded(px(6.))
                                    .bg(p.surface_subtle)
                                    .border_1()
                                    .border_color(p.border)
                                    .font_family("Menlo")
                                    .text_xs()
                                    .text_color(p.text)
                                    .child(sql),
                            )
                        })
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("mdl-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("mdl-confirm")
                                .danger()
                                .small()
                                .label(confirm_label.clone())
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.execute_confirm_modal(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::ConfirmQueryUpdate { sql, .. } => modal_shell(
                t(Msg::ConfirmUpdate),
                px(560.),
                p,
                cx,
                v_flex()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_xs()
                            .text_color(p.text_secondary)
                            .child(t(Msg::UpdateCellWithSql)),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(px(10.))
                            .rounded(px(6.))
                            .bg(p.surface_subtle)
                            .border_1()
                            .border_color(p.border)
                            .font_family("Menlo")
                            .text_xs()
                            .text_color(p.text)
                            .child(sql.clone()),
                    )
                    .into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("qupd-cancel")
                            .outline()
                            .small()
                            .label(t(Msg::Cancel))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("qupd-confirm")
                            .primary()
                            .small()
                            .label(t(Msg::Update))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.execute_confirm_modal(window, cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::ConfirmQueryDelete {
                sql, row_indexes, ..
            } => {
                let row_count = row_indexes.len();
                let prompt = if row_count == 1 {
                    t_str(Msg::DeleteRowsWithSql).to_string()
                } else {
                    tf(
                        Msg::DeleteRowsWithSqlPlural,
                        &[("count", &row_count.to_string())],
                    )
                };
                modal_shell(
                    t(Msg::ConfirmDelete),
                    px(560.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(10.))
                        .child(div().text_xs().text_color(p.text_secondary).child(prompt))
                        .child(
                            div()
                                .w_full()
                                .p(px(10.))
                                .rounded(px(6.))
                                .bg(p.surface_subtle)
                                .border_1()
                                .border_color(p.border)
                                .font_family("Menlo")
                                .text_xs()
                                .text_color(p.text)
                                .child(sql.clone()),
                        )
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("qdel-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("qdel-confirm")
                                .danger()
                                .small()
                                .label(t(Msg::Delete))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.execute_confirm_modal(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::Notice {
                title,
                message,
                tone,
            } => {
                let body = match tone {
                    NoticeTone::Error => div()
                        .w_full()
                        .p_3()
                        .rounded_md()
                        .bg(p.danger_subtle)
                        .text_sm()
                        .text_color(p.danger)
                        .child(message.clone())
                        .into_any_element(),
                    NoticeTone::Info => div()
                        .w_full()
                        .text_sm()
                        .text_color(p.text_secondary)
                        .child(message.clone())
                        .into_any_element(),
                };
                modal_shell(
                    title.clone(),
                    px(520.),
                    p,
                    cx,
                    body,
                    h_flex()
                        .w_full()
                        .justify_end()
                        .child(
                            Button::new("notice-ok")
                                .primary()
                                .small()
                                .label(t(Msg::Ok))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .into_any_element(),
                )
            }
            _ => return None,
        })
    }
}
