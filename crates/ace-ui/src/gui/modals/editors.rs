//! Field editor and insert-row sheets.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::modals::modal_shell;
use crate::gui::root::AceApp;
use crate::gui::state::ModalState;
use crate::gui::theme::Palette;
use crate::i18n::{t, tf, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_editor_modals(
        &self,
        modal: &ModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        Some(match modal {
            ModalState::FieldEditor {
                column_name,
                is_null,
                textarea,
                ..
            } => {
                let null_on = *is_null;
                let ta = textarea.clone();
                modal_shell(
                    tf(Msg::EditFieldTitle, &[("column", column_name)]),
                    px(620.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .items_center()
                                .child(
                                    Checkbox::new("fe-null")
                                        .with_size(CONTROL_SIZE)
                                        .label(t(Msg::SqlNull))
                                        .checked(null_on)
                                        .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                            if let Some(ModalState::FieldEditor {
                                                is_null, ..
                                            }) = this.modal.as_mut()
                                            {
                                                *is_null = *checked;
                                            }
                                            cx.notify();
                                        })),
                                )
                                .child(div().flex_1())
                                .child(
                                    Button::new("fe-pretty-json")
                                        .ghost()
                                        .xsmall()
                                        .icon(Icon::new(Lucide::Braces).size(px(12.)))
                                        .label(t(Msg::PrettyJson))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.pretty_format_field_editor_json(window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("fe-copy")
                                        .ghost()
                                        .xsmall()
                                        .icon(Icon::new(Lucide::Copy).size(px(12.)))
                                        .label(t(Msg::Copy))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            if let Some(ModalState::FieldEditor {
                                                textarea, ..
                                            }) = &this.modal
                                            {
                                                let val = textarea.read(cx).value().to_string();
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    val,
                                                ));
                                            }
                                        })),
                                ),
                        )
                        .child(
                            div().h(px(280.)).w_full().child(
                                Textarea::new(&ta)
                                    .h(px(280.))
                                    .disabled(null_on)
                                    .with_size(CONTROL_SIZE),
                            ),
                        )
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("fe-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("fe-save")
                                .primary()
                                .small()
                                .label(t(Msg::Save))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_field_editor(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::InsertRow {
                table,
                columns,
                inputs,
                null_flags,
            } => {
                let rows: Vec<AnyElement> = columns
                    .iter()
                    .enumerate()
                    .map(|(idx, col)| {
                        let is_null = null_flags.get(idx).copied().unwrap_or(false);
                        let inp = inputs[idx].clone();
                        h_flex()
                            .w_full()
                            .gap(px(8.))
                            .items_center()
                            .child(
                                div()
                                    .w(px(130.))
                                    .flex_shrink_0()
                                    .text_right()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(col.clone()),
                            )
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&inp).with_size(CONTROL_SIZE).disabled(is_null),
                                ),
                            )
                            .child(
                                Checkbox::new(SharedString::from(format!("ins-null-{idx}")))
                                    .with_size(CONTROL_SIZE)
                                    .label("NULL")
                                    .checked(is_null)
                                    .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                        if let Some(ModalState::InsertRow { null_flags, .. }) =
                                            this.modal.as_mut()
                                        {
                                            if let Some(f) = null_flags.get_mut(idx) {
                                                *f = *checked;
                                            }
                                        }
                                        cx.notify();
                                    })),
                            )
                            .into_any_element()
                    })
                    .collect();

                modal_shell(
                    tf(Msg::InsertRowTitle, &[("table", table)]),
                    px(520.),
                    p,
                    cx,
                    div()
                        .max_h(px(360.))
                        .w_full()
                        .overflow_y_scrollbar()
                        .child(v_flex().w_full().gap(px(7.)).pr(px(6.)).children(rows))
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("ins-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("ins-submit")
                                .primary()
                                .small()
                                .label(t(Msg::InsertRow))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_insert_row(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }
            _ => return None,
        })
    }
}
