use crate::gui::field_editors::{summarize_write_value, FieldEditorMode};
use crate::gui::modals::modal_shell;
use crate::gui::root::{read_input_val, AceApp};
use crate::gui::state::{ModalState, RowEditorModalState};
use crate::gui::theme::Palette;
use crate::gui::design::CONTROL_SIZE;
use crate::i18n::{t, tf, Msg};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::base::Selectable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::Input;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_edit_row_modal(
        &self,
        rs: &RowEditorModalState,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_batch = rs.row_indexes.len() > 1;
        let row_count = rs.row_indexes.len();
        let title = if is_batch {
            tf(
                Msg::BatchEditRowsTitle,
                &[("count", &row_count.to_string()), ("table", &rs.table)],
            )
        } else {
            let display_row = rs.page_offset + rs.row_indexes.first().copied().unwrap_or(0) + 1;
            tf(
                Msg::EditRowTitle,
                &[("row", &display_row.to_string()), ("table", &rs.table)],
            )
        };

        let filter_query = read_input_val(&rs.filter_input, cx).to_ascii_lowercase();
        let changed_count = rs
            .fields
            .iter()
            .filter(|f| Self::row_editor_field_is_modified(f, is_batch, cx))
            .count();

        let status_badge = if changed_count == 0 {
            div()
                .text_xs()
                .text_color(p.text_muted)
                .child(t(Msg::NoColumnsChanged))
                .into_any_element()
        } else {
            let msg = if is_batch {
                tf(
                    Msg::BatchColumnsSelected,
                    &[
                        ("count", &changed_count.to_string()),
                        ("rows", &row_count.to_string()),
                    ],
                )
            } else {
                tf(
                    Msg::ChangedColumnsCount,
                    &[("count", &changed_count.to_string())],
                )
            };
            div()
                .px(px(8.))
                .py(px(2.))
                .rounded(px(4.))
                .bg(p.selected_bg)
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(p.accent)
                .child(msg)
                .into_any_element()
        };

        let field_rows: Vec<AnyElement> = rs
            .fields
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                filter_query.is_empty()
                    || f.name.to_ascii_lowercase().contains(&filter_query)
                    || f.data_type.to_ascii_lowercase().contains(&filter_query)
            })
            .map(|(idx, field)| {
                let is_mod = Self::row_editor_field_is_modified(field, is_batch, cx);
                let is_null = field.is_null;
                let inp = field.input.clone();
                let show_rich = field.rich_value.is_some()
                    || (!is_null && field.editor_mode != FieldEditorMode::Text);

                let mode_icon = match field.editor_mode {
                    FieldEditorMode::Json => Lucide::Braces,
                    FieldEditorMode::Hex => Lucide::Binary,
                    FieldEditorMode::Image => Lucide::Image,
                    FieldEditorMode::Geometry => Lucide::MapPin,
                    FieldEditorMode::Text => Lucide::Maximize2,
                };

                let value_control: AnyElement = if show_rich && !is_null {
                    let current_wv = Self::row_editor_field_write_value(field, cx);
                    let summary = summarize_write_value(&current_wv);
                    h_flex()
                        .w_full()
                        .h(px(26.))
                        .px(px(8.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(5.))
                        .bg(p.surface_subtle)
                        .border_1()
                        .border_color(if is_mod { p.accent } else { p.border })
                        .cursor_pointer()
                        .id(SharedString::from(format!("re-rich-{idx}")))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_field_editor_from_row(idx, window, cx);
                        }))
                        .child(
                            div()
                                .px(px(4.))
                                .py(px(1.))
                                .rounded(px(3.))
                                .bg(p.selected_bg)
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(p.accent)
                                .child(field.editor_mode.badge_label()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(p.text)
                                .child(summary),
                        )
                        .into_any_element()
                } else {
                    Input::new(&inp)
                        .with_size(CONTROL_SIZE)
                        .disabled(is_null)
                        .into_any_element()
                };

                let type_tag = if field.primary_key {
                    if field.data_type.is_empty() {
                        "PRI".into()
                    } else {
                        format!("PRI · {}", field.data_type)
                    }
                } else {
                    field.data_type.clone()
                };

                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .px(px(6.))
                    .py(px(3.))
                    .rounded(px(5.))
                    .when(is_mod, |el| el.bg(p.surface_subtle))
                    .when(is_batch, |el| {
                        el.child(
                            Checkbox::new(SharedString::from(format!("re-apply-{idx}")))
                                .with_size(CONTROL_SIZE)
                                .checked(is_mod)
                                .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                    if let Some(ModalState::EditRow(rs)) = this.modal.as_mut() {
                                        if let Some(f) = rs.fields.get_mut(idx) {
                                            f.modified = *checked;
                                        }
                                        rs.error = None;
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .when(!is_batch, |el| {
                        el.child(
                            div()
                                .size(px(6.))
                                .flex_shrink_0()
                                .rounded_full()
                                .bg(if is_mod { p.accent } else { rgba(0x00000000) }),
                        )
                    })
                    .child(
                        v_flex()
                            .w(px(158.))
                            .flex_shrink_0()
                            .gap(px(1.))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .text_xs()
                                    .font_weight(if is_mod || field.primary_key {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(if is_mod { p.accent } else { p.text })
                                    .child(field.name.clone()),
                            )
                            .when(!type_tag.is_empty(), |el| {
                                el.child(
                                    div()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(px(10.))
                                        .text_color(p.text_muted)
                                        .child(type_tag),
                                )
                            }),
                    )
                    .child(div().flex_1().min_w_0().child(value_control))
                    .child(
                        Button::new(SharedString::from(format!("re-ed-{idx}")))
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(mode_icon).size(px(12.)))
                            .tooltip(t(Msg::OpenFieldEditor))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_field_editor_from_row(idx, window, cx);
                            })),
                    )
                    .child(
                        Checkbox::new(SharedString::from(format!("re-null-{idx}")))
                            .with_size(CONTROL_SIZE)
                            .label("NULL")
                            .checked(is_null)
                            .on_click(cx.listener(move |this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditRow(rs)) = this.modal.as_mut() {
                                    if let Some(f) = rs.fields.get_mut(idx) {
                                        f.is_null = *checked;
                                        if is_batch {
                                            f.modified = true;
                                        }
                                    }
                                    rs.error = None;
                                }
                                cx.notify();
                            })),
                    )
                    .when(!is_batch && is_mod, |el| {
                        el.child(
                            Button::new(SharedString::from(format!("re-rev-{idx}")))
                                .ghost()
                                .xsmall()
                                .icon(Icon::new(Lucide::RotateCcw).size(px(11.)))
                                .tooltip(t(Msg::RevertField))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.revert_row_editor_field(idx, window, cx);
                                })),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        let sql_preview_box: Option<AnyElement> = if rs.show_sql_preview {
            let preview_text = self
                .active_tab()
                .session
                .as_ref()
                .map(|s| match Self::build_row_editor_sql(s, rs, cx) {
                    Ok((stmts, _)) => stmts.join(";\n") + ";",
                    Err(e) => format!("-- {e}"),
                })
                .unwrap_or_default();
            Some(
                div()
                    .w_full()
                    .max_h(px(110.))
                    .rounded(px(6.))
                    .bg(p.code_bg)
                    .border_1()
                    .border_color(p.border)
                    .p(px(8.))
                    .overflow_y_scrollbar()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_family("Consolas")
                            .text_color(p.text_secondary)
                            .child(preview_text),
                    )
                    .into_any_element(),
            )
        } else {
            None
        };

        let body = v_flex()
            .w_full()
            .gap(px(8.))
            .when(is_batch, |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(p.text_secondary)
                        .child(t(Msg::BatchEditHint)),
                )
            })
            .child(
                h_flex()
                    .w_full()
                    .gap(px(8.))
                    .items_center()
                    .child(
                        div().w(px(210.)).child(
                            Input::new(&rs.filter_input)
                                .with_size(CONTROL_SIZE)
                                .cleanable(true),
                        ),
                    )
                    .child(status_badge)
                    .child(div().flex_1())
                    .child(
                        Button::new("re-toggle-sql")
                            .ghost()
                            .xsmall()
                            .selected(rs.show_sql_preview)
                            .icon(Icon::new(Lucide::Code).size(px(12.)))
                            .label(t(Msg::PreviewSql))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(ModalState::EditRow(rs)) = this.modal.as_mut() {
                                    rs.show_sql_preview = !rs.show_sql_preview;
                                }
                                cx.notify();
                            })),
                    ),
            )
            .when_some(rs.error.clone(), |el, err| {
                el.child(
                    h_flex()
                        .w_full()
                        .px(px(10.))
                        .py(px(6.))
                        .gap(px(6.))
                        .items_center()
                        .rounded(px(6.))
                        .bg(p.danger_subtle)
                        .border_1()
                        .border_color(p.danger)
                        .child(
                            Icon::new(Lucide::CircleAlert)
                                .size(px(13.))
                                .text_color(p.danger),
                        )
                        .child(div().flex_1().text_xs().text_color(p.danger).child(err)),
                )
            })
            .child(
                div()
                    .max_h(if rs.show_sql_preview { px(270.) } else { px(380.) })
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().gap(px(5.)).pr(px(6.)).children(field_rows)),
            )
            .when_some(sql_preview_box, |el, preview| el.child(preview))
            .into_any_element();

        let save_label: SharedString = if is_batch {
            tf(Msg::ApplyBatchChanges, &[("rows", &row_count.to_string())]).into()
        } else if changed_count > 0 {
            tf(
                Msg::SaveRowChanges,
                &[("count", &changed_count.to_string())],
            )
            .into()
        } else {
            t(Msg::Save)
        };

        let footer = h_flex()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                Button::new("re-cancel")
                    .outline()
                    .small()
                    .label(t(Msg::Cancel))
                    .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
            )
            .child(
                Button::new("re-save")
                    .primary()
                    .small()
                    .disabled(changed_count == 0)
                    .label(save_label)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.commit_edit_row(window, cx);
                    })),
            )
            .into_any_element();

        modal_shell(title, px(720.), p, cx, body, footer)
    }
}
