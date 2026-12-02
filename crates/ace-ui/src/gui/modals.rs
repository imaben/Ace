//! Clean Sequel Ace modal overlays & sheets.

use crate::gui::design::CONTROL_SIZE;
use crate::gui::loading::{loading_inline, loading_pane};
use crate::gui::root::AceApp;
use crate::gui::state::{ModalState, ServerToolsTab};
use crate::gui::theme::Palette;
use crate::i18n::{t, tf, Msg};
use ace_io::ExportFormat;
use ace_sql::schema::{
    column_option_visible, table_option_visible, ColumnOptionId, TableOptionId, CUSTOM_TYPE_OPTION,
};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::select::Select;
use gpui_kit::component::table::DataTable;
use gpui_kit::component::{h_flex, v_flex, Icon, Sizable as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AceApp {
    pub(crate) fn render_modal_overlay(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let modal = self.modal.as_ref()?;
        let p = Palette::for_app(cx);

        let card: AnyElement = match modal {
            ModalState::Confirm {
                title,
                message,
                confirm_label,
                ..
            } => modal_shell(
                title.clone(),
                px(400.),
                p,
                cx,
                div()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(message.clone())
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
            ),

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

            ModalState::Notice { title, message } => modal_shell(
                title.clone(),
                px(480.),
                p,
                cx,
                div()
                    .text_xs()
                    .text_color(p.text_secondary)
                    .child(message.clone())
                    .into_any_element(),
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
            ),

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

            ModalState::AddDatabase {
                name,
                charset,
                collation,
            } => modal_shell(
                t(Msg::AddDatabase),
                px(420.),
                p,
                cx,
                v_flex()
                    .gap(px(8.))
                    .child(modal_row(
                        t(Msg::Name),
                        Input::new(name).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .child(modal_row(
                        t(Msg::Encoding),
                        Input::new(charset).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .child(modal_row(
                        t(Msg::Collation),
                        Input::new(collation).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("adb-cancel")
                            .outline()
                            .small()
                            .label(t(Msg::Cancel))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("adb-ok")
                            .primary()
                            .small()
                            .label(t(Msg::CreateDatabase))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit_add_database(window, cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::AddTable {
                engine_kind,
                name,
                engine,
                charset,
                collation,
                comment,
            } => {
                let engine_kind = *engine_kind;
                modal_shell(
                    t(Msg::AddTable),
                    px(480.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(8.))
                        .child(modal_row(
                            t(Msg::TableName),
                            Input::new(name).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .when(
                            table_option_visible(engine_kind, TableOptionId::Engine),
                            |el| {
                                el.child(modal_row(
                                    t(Msg::Engine),
                                    Select::new(engine)
                                        .with_size(CONTROL_SIZE)
                                        .menu_width(px(260.)),
                                    p,
                                ))
                            },
                        )
                        .when(
                            table_option_visible(engine_kind, TableOptionId::Charset),
                            |el| {
                                el.child(modal_row(
                                    t(Msg::Encoding),
                                    Select::new(charset)
                                        .with_size(CONTROL_SIZE)
                                        .menu_width(px(260.)),
                                    p,
                                ))
                            },
                        )
                        .when(
                            table_option_visible(engine_kind, TableOptionId::Collation),
                            |el| {
                                el.child(modal_row(
                                    t(Msg::Collation),
                                    Select::new(collation)
                                        .with_size(CONTROL_SIZE)
                                        .menu_width(px(260.)),
                                    p,
                                ))
                            },
                        )
                        .when(
                            table_option_visible(engine_kind, TableOptionId::Comment),
                            |el| {
                                el.child(modal_row(
                                    t(Msg::Comment),
                                    Input::new(comment).with_size(CONTROL_SIZE),
                                    p,
                                ))
                            },
                        )
                        .child(
                            div()
                                .pl(px(108.))
                                .text_size(px(11.))
                                .text_color(p.text_muted)
                                .child(t(Msg::CreatesTableWithAutoincrementId)),
                        )
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("atbl-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("atbl-ok")
                                .primary()
                                .small()
                                .label(t(Msg::CreateTable))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_add_table(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::RenameTable { old_name, new_name } => modal_shell(
                tf(Msg::RenameTableTitle, &[("old", old_name)]),
                px(400.),
                p,
                cx,
                modal_row(
                    t(Msg::NewName),
                    Input::new(new_name).with_size(CONTROL_SIZE),
                    p,
                ),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("rnt-cancel")
                            .outline()
                            .small()
                            .label(t(Msg::Cancel))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("rnt-ok")
                            .primary()
                            .small()
                            .label(t(Msg::Rename))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit_rename_table(window, cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::EditColumn {
                table,
                editing_old_name,
                engine_kind,
                name,
                data_type,
                custom_type,
                length,
                charset,
                collation,
                default_val,
                comment,
                nullable,
                auto_increment,
                unsigned,
                zerofill,
                on_update,
                primary_key,
                ..
            } => {
                let is_edit = editing_old_name.is_some();
                let engine_kind = *engine_kind;
                let typ = data_type
                    .read(cx)
                    .selected_value()
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                let typ_for_options = typ.clone();
                let length_label =
                    if typ.eq_ignore_ascii_case("ENUM") || typ.eq_ignore_ascii_case("SET") {
                        t(Msg::LengthOrValues)
                    } else {
                        t(Msg::Length)
                    };
                let vis =
                    |id: ColumnOptionId| column_option_visible(engine_kind, id, &typ_for_options);
                let mut checks: Vec<AnyElement> = Vec::new();
                if vis(ColumnOptionId::Nullable) {
                    let on = *nullable;
                    checks.push(
                        Checkbox::new("ecol-null")
                            .with_size(CONTROL_SIZE)
                            .label(t(Msg::AllowNullLabel))
                            .checked(on)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditColumn { nullable, .. }) =
                                    this.modal.as_mut()
                                {
                                    *nullable = *checked;
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if vis(ColumnOptionId::AutoIncrement) {
                    let on = *auto_increment;
                    checks.push(
                        Checkbox::new("ecol-ai")
                            .with_size(CONTROL_SIZE)
                            .label(t(Msg::AutoIncrement))
                            .checked(on)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditColumn { auto_increment, .. }) =
                                    this.modal.as_mut()
                                {
                                    *auto_increment = *checked;
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if vis(ColumnOptionId::Unsigned) {
                    let on = *unsigned;
                    checks.push(
                        Checkbox::new("ecol-un")
                            .with_size(CONTROL_SIZE)
                            .label(t(Msg::Unsigned))
                            .checked(on)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditColumn { unsigned, .. }) =
                                    this.modal.as_mut()
                                {
                                    *unsigned = *checked;
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if vis(ColumnOptionId::Zerofill) {
                    let on = *zerofill;
                    checks.push(
                        Checkbox::new("ecol-zf")
                            .with_size(CONTROL_SIZE)
                            .label(t(Msg::Zerofill))
                            .checked(on)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditColumn { zerofill, .. }) =
                                    this.modal.as_mut()
                                {
                                    *zerofill = *checked;
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if vis(ColumnOptionId::OnUpdateCurrentTimestamp) {
                    let on = *on_update;
                    checks.push(
                        Checkbox::new("ecol-ou")
                            .with_size(CONTROL_SIZE)
                            .label(t(Msg::OnUpdateCurrentTimestamp))
                            .checked(on)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditColumn { on_update, .. }) =
                                    this.modal.as_mut()
                                {
                                    *on_update = *checked;
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                if vis(ColumnOptionId::PrimaryKey) {
                    let on = *primary_key;
                    checks.push(
                        Checkbox::new("ecol-pk")
                            .with_size(CONTROL_SIZE)
                            .label(t(Msg::PrimaryKey))
                            .checked(on)
                            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                if let Some(ModalState::EditColumn { primary_key, .. }) =
                                    this.modal.as_mut()
                                {
                                    *primary_key = *checked;
                                }
                                cx.notify();
                            }))
                            .into_any_element(),
                    );
                }
                modal_shell(
                    if is_edit {
                        tf(Msg::EditColumnTitle, &[("table", table)])
                    } else {
                        tf(Msg::AddColumnTitle, &[("table", table)])
                    },
                    px(540.),
                    p,
                    cx,
                    div()
                        .max_h(px(420.))
                        .w_full()
                        .overflow_y_scrollbar()
                        .child(
                            v_flex()
                                .w_full()
                                .gap(px(8.))
                                .pr(px(6.))
                                .child(modal_row(
                                    t(Msg::FieldName),
                                    Input::new(name).with_size(CONTROL_SIZE),
                                    p,
                                ))
                                .child(modal_row(
                                    t(Msg::Type),
                                    Select::new(data_type)
                                        .with_size(CONTROL_SIZE)
                                        .menu_width(px(280.)),
                                    p,
                                ))
                                .when(typ == CUSTOM_TYPE_OPTION, |el| {
                                    el.child(modal_row(
                                        t(Msg::CustomType),
                                        Input::new(custom_type).with_size(CONTROL_SIZE),
                                        p,
                                    ))
                                })
                                .when(vis(ColumnOptionId::Length), |el| {
                                    el.child(modal_row(
                                        length_label,
                                        Input::new(length).with_size(CONTROL_SIZE),
                                        p,
                                    ))
                                })
                                .when(vis(ColumnOptionId::Charset), |el| {
                                    el.child(modal_row(
                                        t(Msg::Encoding),
                                        Select::new(charset)
                                            .with_size(CONTROL_SIZE)
                                            .menu_width(px(280.)),
                                        p,
                                    ))
                                })
                                .when(vis(ColumnOptionId::Collation), |el| {
                                    el.child(modal_row(
                                        t(Msg::Collation),
                                        Select::new(collation)
                                            .with_size(CONTROL_SIZE)
                                            .menu_width(px(280.)),
                                        p,
                                    ))
                                })
                                .child(modal_row(
                                    t(Msg::Default),
                                    Input::new(default_val).with_size(CONTROL_SIZE),
                                    p,
                                ))
                                .when(vis(ColumnOptionId::Comment), |el| {
                                    el.child(modal_row(
                                        t(Msg::Comment),
                                        Input::new(comment).with_size(CONTROL_SIZE),
                                        p,
                                    ))
                                })
                                .when(!checks.is_empty(), |el| {
                                    el.child(
                                        h_flex()
                                            .pl(px(108.))
                                            .gap(px(12.))
                                            .flex_wrap()
                                            .children(checks),
                                    )
                                }),
                        )
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("ecol-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("ecol-ok")
                                .primary()
                                .small()
                                .label(if is_edit {
                                    t(Msg::SaveColumn)
                                } else {
                                    t(Msg::AddColumn)
                                })
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_edit_column(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::AddIndex {
                table,
                name,
                columns,
                unique,
            } => {
                let uniq = *unique;
                modal_shell(
                    tf(Msg::AddIndexTitle, &[("table", table)]),
                    px(430.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(8.))
                        .child(modal_row(
                            t(Msg::IndexName),
                            Input::new(name).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .child(modal_row(
                            t(Msg::Columns),
                            Input::new(columns).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .child(
                            div().pl(px(108.)).child(
                                Checkbox::new("aidx-uniq")
                                    .with_size(CONTROL_SIZE)
                                    .label(t(Msg::UniqueIndex))
                                    .checked(uniq)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        if let Some(ModalState::AddIndex { unique, .. }) =
                                            this.modal.as_mut()
                                        {
                                            *unique = *checked;
                                        }
                                        cx.notify();
                                    })),
                            ),
                        )
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("aidx-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("aidx-ok")
                                .primary()
                                .small()
                                .label(t(Msg::AddIndex))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_add_index(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::AddForeignKey {
                table,
                name,
                column,
                ref_table,
                ref_column,
                on_update,
                on_delete,
            } => modal_shell(
                tf(Msg::AddForeignKeyTitle, &[("table", table)]),
                px(460.),
                p,
                cx,
                v_flex()
                    .gap(px(8.))
                    .child(modal_row(
                        t(Msg::Constraint),
                        Input::new(name).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .child(modal_row(
                        t(Msg::Columns),
                        Input::new(column).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .child(modal_row(
                        t(Msg::RefTable),
                        Input::new(ref_table).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .child(modal_row(
                        t(Msg::RefColumns),
                        Input::new(ref_column).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .child(modal_row(
                        t(Msg::OnUpdate),
                        Input::new(on_update).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .child(modal_row(
                        t(Msg::OnDelete),
                        Input::new(on_delete).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("afk-cancel")
                            .outline()
                            .small()
                            .label(t(Msg::Cancel))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("afk-ok")
                            .primary()
                            .small()
                            .label(t(Msg::AddRelation))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit_add_foreign_key(window, cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::AddTrigger {
                table,
                name,
                timing,
                event,
                body,
            } => {
                let timing_val = timing.clone();
                let event_val = event.clone();
                let body_ent = body.clone();
                modal_shell(
                    tf(Msg::AddTriggerTitle, &[("table", table)]),
                    px(520.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(8.))
                        .child(modal_row(
                            t(Msg::Name),
                            Input::new(name).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .child(modal_row(
                            t(Msg::Timing),
                            h_flex()
                                .gap(px(6.))
                                .children(["BEFORE", "AFTER"].into_iter().map(|t| {
                                    Button::new(SharedString::from(format!("tr-t-{t}")))
                                        .outline()
                                        .xsmall()
                                        .toggled(timing_val == t)
                                        .label(t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(ModalState::AddTrigger { timing, .. }) =
                                                this.modal.as_mut()
                                            {
                                                *timing = t.into();
                                            }
                                            cx.notify();
                                        }))
                                })),
                            p,
                        ))
                        .child(modal_row(
                            t(Msg::Event),
                            h_flex().gap(px(6.)).children(
                                ["INSERT", "UPDATE", "DELETE"].into_iter().map(|e| {
                                    Button::new(SharedString::from(format!("tr-e-{e}")))
                                        .outline()
                                        .xsmall()
                                        .toggled(event_val == e)
                                        .label(e)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(ModalState::AddTrigger { event, .. }) =
                                                this.modal.as_mut()
                                            {
                                                *event = e.into();
                                            }
                                            cx.notify();
                                        }))
                                }),
                            ),
                            p,
                        ))
                        .child(
                            v_flex()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(p.text_secondary)
                                        .child(t(Msg::StatementBody)),
                                )
                                .child(
                                    Textarea::new(&body_ent).h(px(140.)).with_size(CONTROL_SIZE),
                                ),
                        )
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("atrg-cancel")
                                .outline()
                                .small()
                                .label(t(Msg::Cancel))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("atrg-ok")
                                .primary()
                                .small()
                                .label(t(Msg::CreateTrigger))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_add_trigger(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::SaveQueryFavorite { name, .. } => modal_shell(
                t(Msg::SaveQueryFavorite),
                px(400.),
                p,
                cx,
                modal_row(t(Msg::Name), Input::new(name).with_size(CONTROL_SIZE), p),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("sqf-cancel")
                            .outline()
                            .small()
                            .label(t(Msg::Cancel))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("sqf-ok")
                            .primary()
                            .small()
                            .label(t(Msg::Save))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_save_query_favorite(cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::NewGroup { name } => modal_shell(
                t(Msg::NewFavoritesGroup),
                px(380.),
                p,
                cx,
                modal_row(
                    t(Msg::GroupName),
                    Input::new(name).with_size(CONTROL_SIZE),
                    p,
                ),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("ng-cancel")
                            .outline()
                            .small()
                            .label(t(Msg::Cancel))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("ng-ok")
                            .primary()
                            .small()
                            .label(t(Msg::CreateGroup))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_new_group(cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::Export {
                source_label,
                result,
                path,
                format,
                gzip,
                status,
                ..
            } => {
                let fmt_val = *format;
                let gz = *gzip;
                let row_count = result.rows.len();
                modal_shell(
                    tf(
                        Msg::ExportTitle,
                        &[("source", source_label), ("count", &row_count.to_string())],
                    ),
                    px(490.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(10.))
                        .child(modal_row(
                            t(Msg::Format),
                            h_flex().gap(px(4.)).children(
                                [
                                    (ExportFormat::Sql, "SQL"),
                                    (ExportFormat::Csv, "CSV"),
                                    (ExportFormat::Json, "JSON"),
                                    (ExportFormat::Xml, "XML"),
                                    (ExportFormat::Html, "HTML"),
                                ]
                                .into_iter()
                                .map(|(f, lbl)| {
                                    Button::new(SharedString::from(format!("exp-fmt-{lbl}")))
                                        .outline()
                                        .xsmall()
                                        .toggled(fmt_val == f)
                                        .label(lbl)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.set_export_format(f, window, cx);
                                        }))
                                }),
                            ),
                            p,
                        ))
                        .child(modal_row(
                            t(Msg::OutputPath),
                            Input::new(path).with_size(CONTROL_SIZE),
                            p,
                        ))
                        .child(
                            div().pl(px(108.)).child(
                                Checkbox::new("exp-gz")
                                    .with_size(CONTROL_SIZE)
                                    .label(t(Msg::CompressWithGzip))
                                    .checked(gz)
                                    .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                        if let Some(ModalState::Export { gzip, .. }) =
                                            this.modal.as_mut()
                                        {
                                            *gzip = *checked;
                                        }
                                        cx.notify();
                                    })),
                            ),
                        )
                        .when_some(status.clone(), |el, msg| {
                            el.child(
                                div()
                                    .pl(px(108.))
                                    .text_xs()
                                    .text_color(p.text_secondary)
                                    .child(msg),
                            )
                        })
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            Button::new("exp-close")
                                .outline()
                                .small()
                                .label(t(Msg::Close))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .child(
                            Button::new("exp-run")
                                .primary()
                                .small()
                                .label(t(Msg::Export))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.commit_export(window, cx);
                                })),
                        )
                        .into_any_element(),
                )
            }

            ModalState::ImportSql {
                path,
                running,
                status,
            } => modal_shell(
                t(Msg::ImportSqlFile),
                px(470.),
                p,
                cx,
                v_flex()
                    .gap(px(8.))
                    .child(modal_row(
                        t(Msg::SqlFilePath),
                        Input::new(path).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .when(*running, |el| {
                        el.child(
                            div()
                                .pl(px(108.))
                                .child(loading_inline(t(Msg::ImportingSqlFile), p)),
                        )
                    })
                    .when_some(status.clone(), |el, msg| {
                        el.child(
                            div()
                                .pl(px(108.))
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(msg),
                        )
                    })
                    .into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("imp-close")
                            .outline()
                            .small()
                            .label(t(Msg::Close))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("imp-run")
                            .primary()
                            .small()
                            .loading(*running)
                            .label(t(Msg::Import))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.commit_import_sql(window, cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::FavoritesPlist { path, status } => modal_shell(
                t(Msg::SequelAceFavoritesPlist),
                px(480.),
                p,
                cx,
                v_flex()
                    .gap(px(8.))
                    .child(modal_row(
                        t(Msg::PlistPath),
                        Input::new(path).with_size(CONTROL_SIZE),
                        p,
                    ))
                    .when_some(status.clone(), |el, msg| {
                        el.child(
                            div()
                                .pl(px(108.))
                                .text_xs()
                                .text_color(p.text_secondary)
                                .child(msg),
                        )
                    })
                    .into_any_element(),
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        Button::new("pl-close")
                            .outline()
                            .small()
                            .label(t(Msg::Close))
                            .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                    )
                    .child(
                        Button::new("pl-export")
                            .outline()
                            .small()
                            .label(t(Msg::ExportPlist))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_export_plist(cx);
                            })),
                    )
                    .child(
                        Button::new("pl-import")
                            .primary()
                            .small()
                            .label(t(Msg::ImportPlist))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.commit_import_plist(cx);
                            })),
                    )
                    .into_any_element(),
            ),

            ModalState::ServerTools {
                tab,
                loading,
                processes,
                variables,
                var_filter,
                users,
                proc_table,
                var_table,
                user_table,
                error,
                ..
            } => {
                let active = *tab;
                let is_loading = *loading;
                let procs_empty = processes.is_empty();
                let vars_empty = variables.is_empty();
                let users_empty = users.is_empty();
                let server_info = self
                    .active_tab()
                    .session
                    .as_ref()
                    .and_then(|s| s.server_info.clone());

                let body: AnyElement = match active {
                    ServerToolsTab::Processes => v_flex()
                        .h(px(370.))
                        .w_full()
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .gap(px(6.))
                                .items_center()
                                .child(
                                    Button::new("st-kill-q")
                                        .danger()
                                        .xsmall()
                                        .label(t(Msg::KillQuery))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.kill_selected_process(false, window, cx);
                                        })),
                                )
                                .child(
                                    Button::new("st-kill-c")
                                        .outline()
                                        .xsmall()
                                        .label(t(Msg::KillConnection))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.kill_selected_process(true, window, cx);
                                        })),
                                )
                                .child(div().flex_1())
                                .child(
                                    Button::new("st-ref-p")
                                        .ghost()
                                        .xsmall()
                                        .loading(is_loading)
                                        .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                                        .label(t(Msg::Refresh))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.refresh_server_tools(window, cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .border_1()
                                .border_color(p.border)
                                .rounded(px(6.))
                                .overflow_hidden()
                                .child(loading_pane(
                                    "st-proc-loading",
                                    is_loading,
                                    procs_empty,
                                    t(Msg::LoadingProcesses),
                                    p,
                                    DataTable::new(proc_table)
                                        .stripe(true)
                                        .bordered(false)
                                        .small(),
                                )),
                        )
                        .into_any_element(),
                    ServerToolsTab::Variables => v_flex()
                        .h(px(370.))
                        .w_full()
                        .gap(px(8.))
                        .child(
                            h_flex()
                                .gap(px(8.))
                                .items_center()
                                .child(
                                    div().w(px(260.)).child(
                                        Input::new(var_filter)
                                            .with_size(CONTROL_SIZE)
                                            .cleanable(true)
                                            .prefix(
                                                Icon::new(Lucide::Search)
                                                    .size(px(12.))
                                                    .text_color(p.text_muted),
                                            ),
                                    ),
                                )
                                .child(
                                    Button::new("st-var-apply")
                                        .outline()
                                        .xsmall()
                                        .label(t(Msg::Filter))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.filter_server_variables(cx);
                                        })),
                                )
                                .child(div().flex_1())
                                .child(
                                    Button::new("st-ref-v")
                                        .ghost()
                                        .xsmall()
                                        .loading(is_loading)
                                        .icon(Icon::new(Lucide::RefreshCw).size(px(12.)))
                                        .label(t(Msg::Refresh))
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.refresh_server_tools(window, cx);
                                        })),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .border_1()
                                .border_color(p.border)
                                .rounded(px(6.))
                                .overflow_hidden()
                                .child(loading_pane(
                                    "st-var-loading",
                                    is_loading,
                                    vars_empty,
                                    t(Msg::LoadingVariables),
                                    p,
                                    DataTable::new(var_table)
                                        .stripe(true)
                                        .bordered(false)
                                        .small(),
                                )),
                        )
                        .into_any_element(),
                    ServerToolsTab::Users => v_flex()
                        .h(px(370.))
                        .w_full()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .border_1()
                                .border_color(p.border)
                                .rounded(px(6.))
                                .overflow_hidden()
                                .child(loading_pane(
                                    "st-users-loading",
                                    is_loading,
                                    users_empty,
                                    t(Msg::LoadingUsers),
                                    p,
                                    DataTable::new(user_table)
                                        .stripe(true)
                                        .bordered(false)
                                        .small(),
                                )),
                        )
                        .into_any_element(),
                    ServerToolsTab::ServerInfo => v_flex()
                        .h(px(370.))
                        .w_full()
                        .p(px(12.))
                        .gap(px(8.))
                        .rounded(px(6.))
                        .bg(p.surface_subtle)
                        .children(match server_info {
                            Some(s) => vec![
                                kv_line(t(Msg::Engine), &s.engine_name, p),
                                kv_line(t(Msg::Version), &s.version, p),
                                kv_line(t(Msg::Distribution), &s.version_comment, p),
                                kv_line(t(Msg::Host), &format!("{}:{}", s.host, s.port), p),
                                kv_line(t(Msg::CurrentUser), &s.current_user, p),
                                kv_line(
                                    t(Msg::CurrentDatabase),
                                    s.current_database.as_deref().unwrap_or("—"),
                                    p,
                                ),
                                kv_line(t(Msg::ConnectionCharset), &s.charset, p),
                            ],
                            None => vec![div()
                                .text_xs()
                                .text_color(p.text_muted)
                                .child(t(Msg::ServerInfoUnavailable))
                                .into_any_element()],
                        })
                        .into_any_element(),
                };

                modal_shell(
                    t(Msg::ServerTools),
                    px(760.),
                    p,
                    cx,
                    v_flex()
                        .gap(px(10.))
                        .child(
                            h_flex().gap(px(4.)).children(
                                [
                                    (
                                        ServerToolsTab::Processes,
                                        t(Msg::Processlist),
                                        Lucide::Activity,
                                    ),
                                    (
                                        ServerToolsTab::Variables,
                                        t(Msg::Variables),
                                        Lucide::SlidersHorizontal,
                                    ),
                                    (ServerToolsTab::Users, t(Msg::Users), Lucide::Users),
                                    (
                                        ServerToolsTab::ServerInfo,
                                        t(Msg::ServerInfo),
                                        Lucide::Server,
                                    ),
                                ]
                                .into_iter()
                                .map(|(t, lbl, ic)| {
                                    Button::new(SharedString::from(format!("st-tab-{lbl}")))
                                        .ghost()
                                        .small()
                                        .toggled(active == t)
                                        .icon(Icon::new(ic).size(px(12.)))
                                        .label(lbl)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            if let Some(ModalState::ServerTools { tab, .. }) =
                                                this.modal.as_mut()
                                            {
                                                *tab = t;
                                            }
                                            cx.notify();
                                        }))
                                }),
                            ),
                        )
                        .when_some(error.clone(), |el, err| {
                            el.child(div().text_xs().text_color(p.danger).child(err))
                        })
                        .child(body)
                        .into_any_element(),
                    h_flex()
                        .w_full()
                        .justify_end()
                        .child(
                            Button::new("st-close")
                                .outline()
                                .small()
                                .label(t(Msg::Done))
                                .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                        )
                        .into_any_element(),
                )
            }
        };

        // Backdrop + centered modal.
        // Occlude so wheel events cannot reach scrollers behind the overlay
        // (DataTable's ScrollableMask handles the wheel in the capture phase
        // and would otherwise scroll the main list instead of the dialog).
        Some(
            div()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x00000066))
                .flex()
                .items_center()
                .justify_center()
                .p(px(24.))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.close_modal(cx);
                }))
                .child(card)
                .into_any_element(),
        )
    }
}

fn modal_shell(
    title: impl Into<SharedString>,
    width: Pixels,
    p: Palette,
    cx: &mut Context<AceApp>,
    body: AnyElement,
    footer: AnyElement,
) -> AnyElement {
    let title: SharedString = title.into();
    v_flex()
        .id("modal-card")
        .w(width)
        .max_w_full()
        .rounded(px(10.))
        .bg(p.card_bg)
        .border_1()
        .border_color(p.border)
        .shadow_lg()
        .on_click(|_, _, cx| {
            cx.stop_propagation();
        })
        // Header
        .child(
            h_flex()
                .h(px(40.))
                .w_full()
                .px(px(16.))
                .items_center()
                .justify_between()
                .border_b_1()
                .border_color(p.hairline)
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(title),
                )
                .child(
                    Button::new("mdl-x")
                        .ghost()
                        .xsmall()
                        .icon(Icon::new(Lucide::X).size(px(13.)))
                        .on_click(cx.listener(|this, _, _, cx| this.close_modal(cx))),
                ),
        )
        // Body
        .child(div().w_full().p(px(16.)).child(body))
        // Footer
        .child(
            div()
                .w_full()
                .px(px(16.))
                .py(px(12.))
                .border_t_1()
                .border_color(p.hairline)
                .child(footer),
        )
        .into_any_element()
}

fn modal_row(label: impl Into<SharedString>, field: impl IntoElement, p: Palette) -> AnyElement {
    let label: SharedString = label.into();
    h_flex()
        .w_full()
        .gap(px(10.))
        .items_center()
        .child(
            div()
                .w(px(98.))
                .flex_shrink_0()
                .text_right()
                .text_xs()
                .text_color(p.text_secondary)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(field))
        .into_any_element()
}

fn kv_line(k: impl Into<SharedString>, v: &str, p: Palette) -> AnyElement {
    let k: SharedString = k.into();
    h_flex()
        .w_full()
        .gap(px(12.))
        .child(
            div()
                .w(px(140.))
                .text_xs()
                .text_color(p.text_muted)
                .child(k),
        )
        .child(
            div()
                .flex_1()
                .text_xs()
                .text_color(p.text)
                .child(v.to_string()),
        )
        .into_any_element()
}
